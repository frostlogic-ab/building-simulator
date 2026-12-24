within BuildingSimulatorReference;
model FloorRoom "A room of buildings/two-rooms, built as Room.mo, with a wall to the other room"
  parameter Integer number "1 is the office, 2 the corner office";
  parameter Boolean hasSharedWall "The wall between the rooms is calculated here. The other room has only its surface";
  parameter Integer outsideWalls "To the south, and then to the east";
  parameter Modelica.Units.SI.Area AWindows[outsideWalls];
  parameter Modelica.Units.SI.Length hWindows[outsideWalls];

  Buildings.BoundaryConditions.WeatherData.Bus weaBus;
  Modelica.Thermal.HeatTransfer.Interfaces.HeatPort_a sharedWall if hasSharedWall
    "The surface of the shared wall in the other room";
  Modelica.Thermal.HeatTransfer.Interfaces.HeatPort_a sharedSurface if not hasSharedWall
    "The surface of the shared wall in this room";
  Modelica.Thermal.HeatTransfer.Interfaces.HeatPort_a air "To heat the air";
  Modelica.Thermal.HeatTransfer.Interfaces.HeatPort_a surfaces "To heat the surfaces by radiation";
  output Modelica.Units.NonSI.Temperature_degC TAir = zone.heaPorAir.T - 273.15;

protected
  // As in Room.mo.
  constant Modelica.Units.SI.CoefficientOfHeatTransfer hOutside = 20;
  constant Real RsIndoors(unit = "m2.K/W") = 0.13;
  constant Real RsOutdoors(unit = "m2.K/W") = 0.04;
  constant Integer statesPer200mmConcrete = 8;

  parameter Modelica.Units.SI.Length width = TwoRooms.roomWidth[number];
  parameter Modelica.Units.SI.Length depth = TwoRooms.roomDepth[number];
  parameter Modelica.Units.SI.Length height = TwoRooms.roomHeight[number];
  parameter Modelica.Units.SI.Area AFloor = width*depth;
  parameter Modelica.Units.SI.Area AShared = depth*height;
  parameter Modelica.Units.SI.Area AOutside[2] = {width*height, depth*height} "South and east";
  // To rooms with the same temperature: the north wall, and the west wall of the office.
  parameter Modelica.Units.SI.Area AInner = width*height + (2 - outsideWalls)*depth*height;

  parameter Buildings.HeatTransfer.Data.Solids.Generic outsideWallLayers[3] = {
    Buildings.HeatTransfer.Data.Solids.Generic(
      x = TwoRooms.outsideWallThickness[4 - i],
      k = TwoRooms.outsideWallConductivity[4 - i],
      d = TwoRooms.outsideWallDensity[4 - i],
      c = TwoRooms.outsideWallHeatCapacity[4 - i],
      nStaRef = statesPer200mmConcrete) for i in 1:3};
  parameter Buildings.HeatTransfer.Data.Solids.Generic innerWallLayers[3] = {
    Buildings.HeatTransfer.Data.Solids.Generic(
      x = TwoRooms.innerWallThickness[i],
      k = TwoRooms.innerWallConductivity[i],
      d = TwoRooms.innerWallDensity[i],
      c = TwoRooms.innerWallHeatCapacity[i],
      nStaRef = statesPer200mmConcrete) for i in 1:3};
  parameter Buildings.HeatTransfer.Data.Solids.Generic floorLayers[4] = {
    Buildings.HeatTransfer.Data.Solids.Generic(
      x = TwoRooms.floorThickness[i],
      k = TwoRooms.floorConductivity[i],
      d = TwoRooms.floorDensity[i],
      c = TwoRooms.floorHeatCapacity[i],
      nStaRef = statesPer200mmConcrete) for i in 1:4};
  parameter Buildings.HeatTransfer.Data.OpaqueConstructions.Generic outsideWall(
    final nLay = 3, material = outsideWallLayers);
  parameter Buildings.HeatTransfer.Data.OpaqueConstructions.Generic innerWall(
    final nLay = 3, material = innerWallLayers);
  parameter Buildings.HeatTransfer.Data.OpaqueConstructions.Generic floorSlab(
    final nLay = 4, material = floorLayers);

  parameter Buildings.HeatTransfer.Data.Gases.Argon argon(x = 1);
  parameter Buildings.HeatTransfer.Data.Gases.Air airGas(x = 1);
  parameter Real s[2] = TwoRooms.gapArgonShare "Share of argon";
  parameter Modelica.Units.SI.MolarMass M[2] = {s[i]*argon.MM + (1 - s[i])*airGas.MM for i in 1:2};
  parameter Buildings.HeatTransfer.Data.Gases.Generic fill_[2] = {
    Buildings.HeatTransfer.Data.Gases.Generic(
      x = TwoRooms.gapThickness[i],
      a_k = s[i]*argon.a_k + (1 - s[i])*airGas.a_k,
      b_k = s[i]*argon.b_k + (1 - s[i])*airGas.b_k,
      a_mu = s[i]*argon.a_mu + (1 - s[i])*airGas.a_mu,
      b_mu = s[i]*argon.b_mu + (1 - s[i])*airGas.b_mu,
      a_c = (s[i]*argon.MM*argon.a_c + (1 - s[i])*airGas.MM*airGas.a_c)/M[i],
      b_c = (s[i]*argon.MM*argon.b_c + (1 - s[i])*airGas.MM*airGas.b_c)/M[i],
      MM = M[i]) for i in 1:2};
  // The building file has only the g-value. A clear outer pane and two coated ones like these give
  // 0.50 with the method of EN 410 (validation/README.md).
  constant Real gValueOfPanes = 0.5;
  constant Real tauSun[3] = {0.83, 0.616, 0.616} "Share of the sun that passes a pane";
  constant Real rhoSunOutside[3] = {0.08, 0.22, 0.22} "Share that its outer side reflects";
  constant Real rhoSunInside[3] = {0.08, 0.18, 0.18} "Share that its inner side reflects";
  parameter Buildings.HeatTransfer.Data.Glasses.Generic panes[3] = {
    Buildings.HeatTransfer.Data.Glasses.Generic(
      x = TwoRooms.paneThickness[i],
      k = TwoRooms.paneConductivity[i],
      tauSol = {tauSun[i]},
      rhoSol_a = {rhoSunOutside[i]},
      rhoSol_b = {rhoSunInside[i]},
      absIR_a = TwoRooms.paneEmissivityOutside[i],
      absIR_b = TwoRooms.paneEmissivityInside[i]) for i in 1:3};
  parameter Buildings.HeatTransfer.Data.GlazingSystems.Generic glazing(
    glass = panes,
    gas = fill_,
    UFra = 1/(1/TwoRooms.frameUValue - RsIndoors - RsOutdoors),
    shade = Buildings.HeatTransfer.Data.Shades.Gray());

  Modelica.Blocks.Sources.Constant noGains[3](each k = 0);
  Buildings.ThermalZones.Detailed.MixedAir zone(
    redeclare package Medium = Air,
    AFlo = AFloor,
    hRoo = height,
    nConExt = 0,
    nConExtWin = outsideWalls,
    datConExtWin(
      layers = {outsideWall for i in 1:outsideWalls},
      A = AOutside[1:outsideWalls],
      glaSys = {glazing for i in 1:outsideWalls},
      hWin = hWindows,
      wWin = {AWindows[i]/hWindows[i] for i in 1:outsideWalls},
      fFra = fill(TwoRooms.frameAreaShare, outsideWalls),
      til = fill(Buildings.Types.Tilt.Wall, outsideWalls),
      azi = {if i == 1 then Buildings.Types.Azimuth.S else Buildings.Types.Azimuth.E for i in 1:outsideWalls}),
    nConPar = 2,
    datConPar(
      layers = {floorSlab, innerWall},
      A = {AFloor, AInner/2},
      til = {Buildings.Types.Tilt.Floor, Buildings.Types.Tilt.Wall}),
    nConBou = if hasSharedWall then 1 else 0,
    datConBou(
      layers = {innerWall},
      A = {if hasSharedWall then AShared else 0},
      til = {Buildings.Types.Tilt.Wall}),
    nSurBou = if hasSharedWall then 0 else 1,
    surBou(
      A = {if hasSharedWall then 0 else AShared},
      absIR = {0.9},
      absSol = {0.5},
      til = {Buildings.Types.Tilt.Wall}),
    extConMod = Buildings.HeatTransfer.Types.ExteriorConvection.Fixed,
    hExtFixed = hOutside,
    linearizeRadiation = false,
    m_flow_nominal = 0.01,
    energyDynamics = Modelica.Fluid.Types.Dynamics.FixedInitial,
    X_start = dryAir,
    T_start = TwoRooms.roomSetpoint + 273.15);

initial equation
  assert(abs(TwoRooms.gValue - gValueOfPanes) < 0.005, "The panes of FloorRoom.mo have another g-value than the building");

equation
  connect(weaBus, zone.weaBus);
  connect(noGains.y, zone.qGai_flow);
  connect(air, zone.heaPorAir);
  connect(surfaces, zone.heaPorRad);
  connect(sharedWall, zone.surf_conBou[1]);
  connect(sharedSurface, zone.surf_surBou[1]);
end FloorRoom;
