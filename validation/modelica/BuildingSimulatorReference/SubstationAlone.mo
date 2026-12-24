within BuildingSimulatorReference;
model SubstationAlone "The substation with the flow that its pump is built for. Without an event it settles at half its load"
  constant Modelica.Units.SI.Time never = 1e12;
  parameter Modelica.Units.SI.Time loadStep = never "The water from the building gets colder, so that the load doubles";
  parameter Modelica.Units.SI.Time pumpStopped = never "The pump stops, and the control valve closes";

  output Modelica.Units.SI.MassFlowRate buildingFlow = water.m_flow_in;
  output Modelica.Units.NonSI.Temperature_degC TReturn = water.T_in - 273.15;
  output Modelica.Units.NonSI.Temperature_degC TDistrict = district.y - 273.15;

  Substation substation;

protected
  constant Modelica.Units.SI.TemperatureDifference dTFull = TwoRooms.buildingWaterOut - TwoRooms.buildingWaterIn;
  DistrictSupply district(TOutdoor = TwoRooms.outdoorTemperature + 273.15);
  Modelica.Blocks.Sources.Ramp pump(
    height = -1, offset = 1, startTime = pumpStopped, duration = 10);
  Modelica.Blocks.Sources.Ramp return_(
    height = -dTFull/2,
    offset = TwoRooms.buildingWaterOut - dTFull/2 + 273.15,
    startTime = loadStep,
    duration = 30);
  Buildings.Fluid.Sources.MassFlowSource_T water(
    redeclare package Medium = Water, use_m_flow_in = true, use_T_in = true, nPorts = 1);
  Buildings.Fluid.Sources.Boundary_pT out(redeclare package Medium = Water, nPorts = 1);

equation
  water.m_flow_in = pump.y*TwoRooms.pumpFlow/1000*Water.d_const;
  connect(return_.y, water.T_in);
  substation.isPumpOn = time < pumpStopped;
  connect(district.y, substation.TDistrict);
  connect(water.ports[1], substation.back);
  connect(substation.supply, out.ports[1]);
end SubstationAlone;
