within BuildingSimulatorReference;
model ChilledBeamSteps "A chilled beam with supply air, with the data of a maker: Buildings.Fluid.HeatExchangers.ActiveBeams.Cooling"
  package Data = Buildings.Fluid.HeatExchangers.ActiveBeams.Data;
  // TROX DID 632A, nozzle H, 6 ft long. The library has its own table of the data sheet.
  parameter Data.Generic beamData = Data.Trox.DID632A_nozzleH_length6ft_cooling();

  output Modelica.Units.NonSI.Temperature_degC TRoom = room.y;
  output Modelica.Units.NonSI.Temperature_degC TWaterIn = cold;
  output Modelica.Units.SI.MassFlowRate waterFlow = water.y*beamData.mWat_flow_nominal;
  output Real airFlow(unit = "l/s") = air.y*beamData.mAir_flow_nominal/1.2*1000;
  output Modelica.Units.NonSI.Temperature_degC TWaterOut = leaving.T - 273.15;
  output Modelica.Units.SI.HeatFlowRate Q_flow = beam.heaPor.Q_flow "From the room to the water";

protected
  constant Real cold(unit = "degC") = 14 "10 K below the room, as in the data sheet";
  // Only what the data sheet covers: from 71% to 129% of the supply air.
  Modelica.Blocks.Sources.TimeTable water(
    table = [0, 1; 1800, 1; 1810, 0.5; 3600, 0.5; 3610, 1/3; 5400, 1/3; 5410, 1; 12600, 1]);
  Modelica.Blocks.Sources.TimeTable air(
    table = [0, 1; 5400, 1; 5410, 0.714286; 7200, 0.714286; 7210, 1.2857; 9000, 1.2857; 9010, 1; 12600, 1]);
  Modelica.Blocks.Sources.TimeTable room(
    table = [0, 24; 9000, 24; 9010, 19; 10800, 19; 10810, 24; 12600, 24]);

  Buildings.Fluid.HeatExchangers.ActiveBeams.Cooling beam(
    redeclare package MediumWat = Water,
    redeclare package MediumAir = Air,
    perCoo = beamData,
    TWatCoo_start = 293.15,
    energyDynamics = Modelica.Fluid.Types.Dynamics.FixedInitial);
  Buildings.Fluid.Sources.MassFlowSource_T waterIn(
    redeclare package Medium = Water, use_m_flow_in = true, T = cold + 273.15, nPorts = 1);
  Buildings.Fluid.Sources.Boundary_pT waterOut(redeclare package Medium = Water, nPorts = 1);
  Buildings.Fluid.Sensors.TemperatureTwoPort leaving(
    redeclare package Medium = Water,
    m_flow_nominal = beamData.mWat_flow_nominal,
    allowFlowReversal = false,
    tau = 0);
  Buildings.Fluid.Sources.MassFlowSource_T airIn(
    redeclare package Medium = Air, use_m_flow_in = true, T = 291.15, X = dryAir, nPorts = 1);
  Buildings.Fluid.Sources.Boundary_pT airOut(redeclare package Medium = Air, nPorts = 1);
  Modelica.Thermal.HeatTransfer.Sources.PrescribedTemperature roomAir;

equation
  waterIn.m_flow_in = waterFlow;
  airIn.m_flow_in = air.y*beamData.mAir_flow_nominal;
  roomAir.T = TRoom + 273.15;
  connect(waterIn.ports[1], beam.watCoo_a);
  connect(beam.watCoo_b, leaving.port_a);
  connect(leaving.port_b, waterOut.ports[1]);
  connect(airIn.ports[1], beam.air_a);
  connect(beam.air_b, airOut.ports[1]);
  connect(roomAir.port, beam.heaPor);
end ChilledBeamSteps;
