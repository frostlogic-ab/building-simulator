within BuildingSimulatorReference;
model Room "The open office: Buildings.ThermalZones.Detailed.MixedAir with every wall layer discretized"
  parameter Modelica.Units.SI.Temperature TOut = Building.outdoorTemperature + 273.15
    "Outdoor temperature";
  parameter Modelica.Units.SI.Temperature T_start = Building.roomSetpoint + 273.15
    "Start temperature of the air and of all walls";

  Modelica.Fluid.Vessels.BaseClasses.VesselFluidPorts_b ports[2](redeclare each package Medium = Air)
    "Supply and extract air";
  output Modelica.Units.NonSI.Temperature_degC TAir = zone.heaPorAir.T - 273.15;
  output Modelica.Units.NonSI.Temperature_degC TRad = zone.heaPorRad.T - 273.15
    "Mean radiant temperature";

protected
  // ISO 6946: convection at 4 m/s wind, and surface resistances indoors and
  // outdoors. The U-value of a frame includes these resistances, but the
  // library adds them itself.
  constant Modelica.Units.SI.CoefficientOfHeatTransfer hOutside = 20;
  constant Real RsIndoors(unit = "m2.K/W") = 0.13;
  constant Real RsOutdoors(unit = "m2.K/W") = 0.04;
  // Finer than the library default of 3 states in 0.2 m of concrete.
  constant Integer statesPer200mmConcrete = 8;

  parameter Modelica.Units.SI.Area AFloor = Building.roomWidth*Building.roomDepth;
  parameter Modelica.Units.SI.Area ASouth = Building.roomWidth*Building.roomHeight;
  parameter Modelica.Units.SI.Area AInner = (Building.roomWidth + 2*Building.roomDepth)*Building.roomHeight;
  parameter Modelica.Units.SI.Area AWindows = sum(Building.windowWidth .* Building.windowHeight);

  // The library counts layers from the outside, the building files from the room.
  parameter Buildings.HeatTransfer.Data.Solids.Generic outsideWallLayers[3] = {
    Buildings.HeatTransfer.Data.Solids.Generic(
      x = Building.outsideWallThickness[4 - i],
      k = Building.outsideWallConductivity[4 - i],
      d = Building.outsideWallDensity[4 - i],
      c = Building.outsideWallHeatCapacity[4 - i],
      nStaRef = statesPer200mmConcrete) for i in 1:3};
  parameter Buildings.HeatTransfer.Data.Solids.Generic innerWallLayers[3] = {
    Buildings.HeatTransfer.Data.Solids.Generic(
      x = Building.innerWallThickness[i],
      k = Building.innerWallConductivity[i],
      d = Building.innerWallDensity[i],
      c = Building.innerWallHeatCapacity[i],
      nStaRef = statesPer200mmConcrete) for i in 1:3};
  parameter Buildings.HeatTransfer.Data.Solids.Generic floorLayers[4] = {
    Buildings.HeatTransfer.Data.Solids.Generic(
      x = Building.floorThickness[i],
      k = Building.floorConductivity[i],
      d = Building.floorDensity[i],
      c = Building.floorHeatCapacity[i],
      nStaRef = statesPer200mmConcrete) for i in 1:4};
  parameter Buildings.HeatTransfer.Data.OpaqueConstructions.Generic outsideWall(
    final nLay = 3, material = outsideWallLayers);
  parameter Buildings.HeatTransfer.Data.OpaqueConstructions.Generic innerWall(
    final nLay = 3, material = innerWallLayers);
  parameter Buildings.HeatTransfer.Data.OpaqueConstructions.Generic floorSlab(
    final nLay = 4, material = floorLayers);

  // Argon with some air, mixed by share.
  parameter Buildings.HeatTransfer.Data.Gases.Argon argon(x = 1);
  parameter Buildings.HeatTransfer.Data.Gases.Air air(x = 1);
  parameter Real s[2] = Building.gapArgonShare "Share of argon";
  parameter Modelica.Units.SI.MolarMass M[2] = {s[i]*argon.MM + (1 - s[i])*air.MM for i in 1:2};
  parameter Buildings.HeatTransfer.Data.Gases.Generic fill[2] = {
    Buildings.HeatTransfer.Data.Gases.Generic(
      x = Building.gapThickness[i],
      a_k = s[i]*argon.a_k + (1 - s[i])*air.a_k,
      b_k = s[i]*argon.b_k + (1 - s[i])*air.b_k,
      a_mu = s[i]*argon.a_mu + (1 - s[i])*air.a_mu,
      b_mu = s[i]*argon.b_mu + (1 - s[i])*air.b_mu,
      a_c = (s[i]*argon.MM*argon.a_c + (1 - s[i])*air.MM*air.a_c)/M[i],
      b_c = (s[i]*argon.MM*argon.b_c + (1 - s[i])*air.MM*air.b_c)/M[i],
      MM = M[i]) for i in 1:2};
  parameter Buildings.HeatTransfer.Data.Glasses.Generic panes[3] = {
    Buildings.HeatTransfer.Data.Glasses.Generic(
      x = Building.paneThickness[i],
      k = Building.paneConductivity[i],
      absIR_a = Building.paneEmissivityOutside[i],
      absIR_b = Building.paneEmissivityInside[i]) for i in 1:3};
  parameter Buildings.HeatTransfer.Data.GlazingSystems.Generic glazing(
    glass = panes,
    gas = fill,
    UFra = 1/(1/Building.frameUValue - RsIndoors - RsOutdoors),
    shade = Buildings.HeatTransfer.Data.Shades.Gray());

  ConstantWeather weather(final TOut = TOut);
  Modelica.Blocks.Sources.Constant noGains[3](each k = 0);

  // A space with the same temperature on the other side of the floor, ceiling
  // and inner walls is the same as this room on both sides of them: one floor
  // slab whose underside is the ceiling, and half the inner walls.
  Buildings.ThermalZones.Detailed.MixedAir zone(
    redeclare package Medium = Air,
    AFlo = AFloor,
    hRoo = Building.roomHeight,
    nConExt = 0,
    nConExtWin = 1,
    datConExtWin(
      layers = {outsideWall},
      A = {ASouth},
      glaSys = {glazing},
      hWin = {Building.windowHeight[1]},
      wWin = {AWindows/Building.windowHeight[1]},
      fFra = {Building.frameAreaShare},
      til = {Buildings.Types.Tilt.Wall},
      azi = {Buildings.Types.Azimuth.S}),
    nConPar = 2,
    datConPar(
      layers = {floorSlab, innerWall},
      A = {AFloor, AInner/2},
      til = {Buildings.Types.Tilt.Floor, Buildings.Types.Tilt.Wall}),
    nConBou = 0,
    nSurBou = 0,
    nPorts = 2,
    extConMod = Buildings.HeatTransfer.Types.ExteriorConvection.Fixed,
    hExtFixed = hOutside,
    linearizeRadiation = false,
    m_flow_nominal = airMassFlow,
    energyDynamics = Modelica.Fluid.Types.Dynamics.FixedInitial,
    X_start = dryAir,
    T_start = T_start);

equation
  connect(weather.weaBus, zone.weaBus);
  connect(noGains.y, zone.qGai_flow);
  connect(ports, zone.ports);
end Room;
